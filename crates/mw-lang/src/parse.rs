use crate::{
    Error,
    tokens::{Token, Tokens, is_line_break},
};
use mw_core::{Call, Id, Operation, Recipe, Registry};
use std::collections::{BTreeMap, BTreeSet};

/// Parse a script without running any operation. Defaults and omitted versions
/// resolve in the host's session. Store references are checked for syntax only.
pub fn parse<T>(source: &str, registry: &Registry<T>) -> Result<Recipe, Error> {
    let mut tokens = Tokens::new(source);
    let mut recipe = Recipe::default();
    let mut chains = BTreeMap::new();
    let mut outputs = BTreeMap::new();
    let mut units_set = false;

    tokens.skip_lines();
    while !tokens.next.raw.is_empty() {
        let first = tokens.take();
        let name = first.name("a result name or directive")?;
        if tokens.eat("=") {
            if chains.contains_key(&name) {
                return Err(first.error("a unique result name"));
            }
            chains.insert(name, tokens.chain(registry)?);
        } else {
            match first.raw {
                "units" => {
                    if units_set {
                        return Err(first.error("only one units statement"));
                    }
                    units_set = true;
                    recipe.settings.units = tokens.nonblank("a nonblank unit")?;
                }
                "part" => {
                    let at = tokens.next;
                    let part = tokens.nonblank("a nonblank part name")?;
                    if outputs.contains_key(&part) {
                        return Err(at.error("a unique part name"));
                    }
                    tokens.expect("=")?;
                    let token = tokens.take();
                    outputs.insert(part, (token.name("a result name")?, token));
                }
                "input" => {
                    let at = tokens.take();
                    let name = at.name("a provenance name")?;
                    if recipe.inputs.contains_key(&name) {
                        return Err(at.error("a unique provenance name"));
                    }
                    tokens.expect("=")?;
                    let token = tokens.take();
                    let id = Id::try_from(token.raw.to_owned())
                        .map_err(|_| token.error("a 64-digit hex input ID"))?;
                    recipe.inputs.insert(name, id);
                }
                _ => return Err(tokens.next.error("'=' after the result name")),
            }
        }
        if !tokens.next.raw.is_empty() && !is_line_break(tokens.next.raw) {
            return Err(tokens.next.error("end of line"));
        }
        tokens.skip_lines();
    }

    validate(&chains)?;
    if outputs.is_empty() {
        return Err(tokens.next.error("at least one 'part name=result'"));
    }
    for (part, (name, at)) in outputs {
        if !chains.contains_key(&name) {
            return Err(at.error("a defined result for this part"));
        }
        recipe.outputs.insert(part, name);
    }
    expand(chains, &mut recipe);
    Ok(recipe)
}

struct Input<'s> {
    name: String,
    at: Token<'s>,
    kind: &'static str,
}

struct Step<'s> {
    call: Call,
    inputs: Vec<Input<'s>>,
}

struct Chain<'s> {
    steps: Vec<Step<'s>>,
    output: &'static str,
}

impl Chain<'_> {
    fn dependencies(&self) -> impl Iterator<Item = &Input<'_>> {
        self.steps.iter().flat_map(|step| &step.inputs)
    }
}

impl<'s> Tokens<'s> {
    fn nonblank(&mut self, expected: &str) -> Result<String, Error> {
        let at = self.take();
        let name = at.name(expected)?;
        if name.trim().is_empty() {
            return Err(at.error(expected));
        }
        Ok(name)
    }

    fn chain<T>(&mut self, registry: &Registry<T>) -> Result<Chain<'s>, Error> {
        let mut steps = Vec::new();
        let mut previous = None;
        loop {
            let at = self.take();
            let name = at.name("an operation name")?;
            let op = registry.get(&name).map_err(|_| {
                at.unknown(
                    "a registered operation",
                    &name,
                    registry.operations().map(|o| o.name),
                )
            })?;
            let version = if self.eat("@") {
                let pin = self.take();
                if pin.raw.parse::<u32>() != Ok(op.version) {
                    return Err(pin.error(format!("version {} of {name}", op.version)));
                }
                Some(op.version)
            } else {
                None
            };
            if let Some(kind) = previous
                && op.inputs.first() != Some(&kind)
            {
                return Err(at.error(format!("an operation taking {kind} as first input")));
            }
            let mut call = Call {
                op: name,
                version,
                location: Some(format!("{}:{}", at.line, at.column)),
                inputs: Vec::new(),
                params: BTreeMap::new(),
            };
            let inputs = self.arguments(op, &mut call, previous.is_some())?;
            steps.push(Step { call, inputs });
            if !self.eat("|") {
                return Ok(Chain {
                    steps,
                    output: op.output,
                });
            }
            previous = Some(op.output);
        }
    }

    fn arguments<T>(
        &mut self,
        op: &Operation<T>,
        call: &mut Call,
        piped: bool,
    ) -> Result<Vec<Input<'s>>, Error> {
        let mut inputs = Vec::new();
        let mut count = usize::from(piped);
        while !matches!(self.next.raw, "" | "|") && !is_line_break(self.next.raw) {
            let token = self.take();
            let key = token.name("an input name or key=value")?;
            if self.eat("=") {
                let param = op.params.iter().find(|p| p.name == key).ok_or_else(|| {
                    token.unknown(
                        &format!("a parameter of {}", op.name),
                        &key,
                        op.params.iter().map(|p| p.name),
                    )
                })?;
                if let Some(kind) = op.inputs.get(count) {
                    return Err(token.error(format!(
                        "input {} of kind {kind} before parameters",
                        count + 1
                    )));
                }
                if call.params.contains_key(&key) {
                    return Err(token.error("each parameter only once"));
                }
                call.params.insert(key, self.value(param.kind)?);
            } else {
                if !call.params.is_empty() {
                    return Err(token.error("key=value (inputs must precede parameters)"));
                }
                let kind = op
                    .inputs
                    .get(count)
                    .or_else(|| op.inputs.last().filter(|_| op.repeat_last))
                    .ok_or_else(|| {
                        token.error(format!(
                            "at most {} inputs for {}, then key=value",
                            op.inputs.len(),
                            op.name
                        ))
                    })?;
                inputs.push(Input {
                    name: key,
                    at: token,
                    kind,
                });
                count += 1;
            }
        }
        if let Some(kind) = op.inputs.get(count) {
            return Err(self.next.error(format!(
                "input {} of kind {kind} for {}",
                count + 1,
                op.name
            )));
        }
        for param in &op.params {
            if param.default.is_none() && !call.params.contains_key(param.name) {
                return Err(self
                    .next
                    .error(format!("{}={:?} for {}", param.name, param.kind, op.name)));
            }
        }
        Ok(inputs)
    }
}

// An explicit stack permits forward references and arbitrarily deep graphs.
// Each edge keeps its token so a cycle points to the reference that closes it.
fn validate(chains: &BTreeMap<String, Chain<'_>>) -> Result<(), Error> {
    let mut finished = BTreeMap::new();
    for (name, chain) in chains {
        if finished.contains_key(name) {
            continue;
        }
        finished.insert(name, false);
        let mut stack = vec![(name, chain.dependencies())];
        while let Some((label, edges)) = stack.last_mut() {
            let Some(input) = edges.next() else {
                finished.insert(*label, true);
                stack.pop();
                continue;
            };
            let Some(child) = chains.get(&input.name) else {
                return Err(input.at.error("a defined input result"));
            };
            if child.output != input.kind {
                return Err(input
                    .at
                    .error(format!("a {} input, got {}", input.kind, child.output)));
            }
            match finished.get(&input.name) {
                Some(true) => {}
                Some(false) => return Err(input.at.error("an acyclic input (cycle in recipe)")),
                None => {
                    finished.insert(&input.name, false);
                    stack.push((&input.name, child.dependencies()));
                }
            }
        }
    }
    Ok(())
}

// Allocate labels only after checking the author's references. A typo must
// never become a reference to an otherwise anonymous intermediate result.
fn expand(chains: BTreeMap<String, Chain<'_>>, recipe: &mut Recipe) {
    let reserved: BTreeSet<_> = chains
        .keys()
        .filter(|s| s.starts_with('_'))
        .cloned()
        .collect();
    let mut next = 0_usize;
    for (name, chain) in chains {
        let mut previous = None;
        let mut steps = chain.steps.into_iter().peekable();
        while let Some(Step { mut call, inputs }) = steps.next() {
            call.inputs.extend(previous);
            call.inputs
                .extend(inputs.into_iter().map(|input| input.name));
            if steps.peek().is_none() {
                recipe.nodes.insert(name, call);
                break;
            }
            let label = loop {
                next += 1;
                let candidate = format!("_{next}");
                if !reserved.contains(&candidate) {
                    break candidate;
                }
            };
            recipe.nodes.insert(label.clone(), call);
            previous = Some(label);
        }
    }
}
