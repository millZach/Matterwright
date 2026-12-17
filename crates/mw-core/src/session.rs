use crate::{
    Artifact, CacheSource, Error, Id, Node, OperationStats, Params, Recipe, Registry, Result,
    RunStats, Scene, Store, Value, stats,
};
use std::{collections::HashMap, path::Path, sync::Arc, time::Instant};

struct Entry<T> {
    value: Arc<T>,
    bytes: usize,
    last_used: u64,
}

struct Cache<T> {
    entries: HashMap<Id, Entry<T>>,
    budget: usize,
    used: usize,
    clock: u64,
}

impl<T: Artifact> Cache<T> {
    fn get(&mut self, id: Id) -> Option<Arc<T>> {
        let entry = self.entries.get_mut(&id)?;
        self.clock += 1;
        entry.last_used = self.clock;
        Some(entry.value.clone())
    }

    fn insert(&mut self, id: Id, value: Arc<T>) {
        let bytes = value.byte_size().max(1);
        if bytes > self.budget {
            return;
        }
        while self.budget - self.used < bytes {
            let oldest = *self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .unwrap()
                .0;
            self.used -= self.entries.remove(&oldest).unwrap().bytes;
        }
        self.clock += 1;
        self.used += bytes;
        self.entries.insert(
            id,
            Entry {
                value,
                bytes,
                last_used: self.clock,
            },
        );
    }
}

/// One host's project folder, registry, object cache and run counters.
pub struct Session<T> {
    token: Arc<()>,
    registry: Registry<T>,
    store: Store,
    cache: Cache<T>,
    stats: RunStats,
}

impl<T: Artifact> Session<T> {
    pub const DEFAULT_BUDGET: usize = 16 * 1024 * 1024;
    pub const DEFAULT_PROJECT: &'static str = ".matterwright";

    pub fn open(project: impl AsRef<Path>, registry: Registry<T>, budget: usize) -> Result<Self> {
        Ok(Self {
            token: Arc::new(()),
            registry,
            store: Store::open(project).map_err(Error::new)?,
            cache: Cache {
                entries: HashMap::new(),
                budget,
                used: 0,
                clock: 0,
            },
            stats: RunStats::default(),
        })
    }

    pub fn registry(&self) -> &Registry<T> {
        &self.registry
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Start a run. Reuse objects across runs, but reset the operation counters.
    pub fn prepare(&mut self, recipe: Recipe) -> Result<Scene> {
        self.stats = RunStats::default();
        recipe.prepare(&self.registry, &self.store, self.token.clone())
    }

    pub(crate) fn check_scene(&self, scene: &Scene) -> Result<()> {
        if !Arc::ptr_eq(&self.token, &scene.session) {
            return Err(Error::new(
                "scene belongs to another session, prepare its recipe here first",
            ));
        }
        Ok(())
    }

    pub fn stats(&mut self) -> &RunStats {
        self.stats.peak_memory_bytes = stats::peak_memory();
        &self.stats
    }

    fn output<'a>(&self, scene: &'a Scene, part: &str) -> Result<&'a String> {
        self.check_scene(scene)?;
        scene
            .outputs
            .get(part)
            .ok_or_else(|| Error::new(format!("unknown part {part}")))
    }

    fn visit(&mut self, node: &Node, source: CacheSource, start: Instant) {
        self.stats.record(OperationStats {
            operation: node.op.clone(),
            node: node.id,
            source,
            elapsed_ns: start.elapsed().as_nanos() as u64,
        });
    }

    /// Record a visit only on a hit. A miss goes through normal evaluation.
    pub fn cached_measurements(
        &mut self,
        scene: &Scene,
        part: &str,
        valid: impl FnOnce(&serde_json::Value) -> bool,
    ) -> Option<serde_json::Value> {
        let node = &scene.nodes[self.output(scene, part).ok()?];
        let start = Instant::now();
        let measurements = self.store.measurements(node.id).filter(valid)?;
        self.visit(node, CacheSource::Measurements, start);
        Some(measurements)
    }

    /// Remember a part's measurements. Fail only if its artifact cannot be kept on disk.
    pub fn save_measurements(
        &self,
        scene: &Scene,
        part: &str,
        artifact: &T,
        measurements: &serde_json::Value,
    ) -> Result<()> {
        let label = self.output(scene, part)?;
        self.store
            .save_measurements(scene.nodes[label].id, artifact, measurements)
            .map_err(|e| scene.error(label, e.to_string()))
    }

    /// Evaluate only the requested part. A hit skips the entire input subgraph.
    pub fn evaluate(&mut self, scene: &Scene, part: &str) -> Result<Arc<T>> {
        self.evaluate_with(scene, part, |_| {})
    }

    /// Let a host start reading a newly computed output while it is published.
    /// The callback does not run for inputs or cache hits. Publication can still
    /// fail, so use its result only after evaluation succeeds.
    pub fn evaluate_with(
        &mut self,
        scene: &Scene,
        part: &str,
        mut on_computed: impl FnMut(&Arc<T>),
    ) -> Result<Arc<T>> {
        let label = self.output(scene, part)?;
        let mut stack = vec![(label, false)];
        let mut values = Vec::new();
        while let Some((name, ready)) = stack.pop() {
            let node = &scene.nodes[name];
            let start = Instant::now();
            let (value, source) = if ready {
                let first = values.len() - node.inputs.len();
                let value = self.compute(node, &values[first..]).map(Arc::new);
                values.truncate(first);
                let value = value.and_then(|value| {
                    if stack.is_empty() {
                        on_computed(&value);
                    }
                    self.store
                        .write("objects", node.id, |writer| value.encode(writer))
                        .map_err(|e| e.to_string())?;
                    Ok(value)
                });
                (value, CacheSource::Computed)
            } else if let Some(value) = self.cache.get(node.id) {
                (Ok(value), CacheSource::Memory)
            } else if let Some(value) = self.store.object(node.id).transpose() {
                (value.map(Arc::new), CacheSource::Disk)
            } else {
                stack.push((name, true));
                stack.extend(node.inputs.iter().rev().map(|n| (n, false)));
                continue;
            };
            if source != CacheSource::Memory
                && let Ok(value) = &value
            {
                self.cache.insert(node.id, value.clone());
            }
            let source = if value.is_err() {
                CacheSource::Failed
            } else {
                source
            };
            self.visit(node, source, start);
            values.push(value.map_err(|e| scene.error(name, e))?);
        }
        Ok(values.pop().unwrap())
    }

    fn compute(&self, node: &Node, inputs: &[Arc<T>]) -> Result<T, String> {
        let op = self.registry.get(&node.op)?;
        if op.version != node.version {
            return Err("operation version changed, prepare the recipe again".into());
        }
        let mut params = node.params.clone();
        for p in &op.params {
            if let Value::Literal { literal } = params[p.name] {
                params.insert(p.name.into(), p.kind.load(literal, &self.store)?);
            }
        }
        (op.evaluate)(Params(params), inputs)
    }
}
