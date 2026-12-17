// CPU bridge to OpenSubdiv Far. One call owns all native tables and buffers.
#include <opensubdiv/far/patchMap.h>
#include <opensubdiv/far/patchTableFactory.h>
#include <opensubdiv/far/primvarRefiner.h>
#include <opensubdiv/far/topologyDescriptor.h>
#include <algorithm>
#include <memory>
#include <vector>

namespace {
using namespace OpenSubdiv;
using Triple = double[3];

// Intermediate points own their coordinates. The final uniform pass writes
// through references to the Rust buffer in the order the output grid needs.
template<class Storage>
struct Vertex {
    Storage xyz;
    void Clear() { std::fill_n(xyz, 3, 0.0); }
    template<class T>
    void AddWithWeight(Vertex<T> const &p, double w) {
        for (int i = 0; i < 3; ++i) xyz[i] += w * p.xyz[i];
    }
};
using Point = Vertex<Triple>;

bool limit(Far::TopologyRefiner &ref, Triple const *cage, Triple *samples, int count) {
    Far::PatchTableFactory::Options options(3); // Blender modifier's default quality
    options.useInfSharpPatch = true;
    // Matches the transition at smooth boundary corners in the Blender fixtures.
    options.generateLegacySharpCornerPatches = true;
    options.generateVaryingTables = false;
    options.generateVaryingLocalPoints = false;
    options.SetPatchPrecision<double>();
    ref.RefineAdaptive(options.GetRefineAdaptiveOptions());
    std::unique_ptr<Far::PatchTable> table(Far::PatchTableFactory::Create(ref, options));
    if (!table) return false;

    // Adaptive patches may address vertices from any level, plus local points
    // for the Gregory patches around extraordinary vertices.
    int total = ref.GetNumVerticesTotal();
    std::vector<Point> points(total + table->GetNumLocalPoints());
    int offset = ref.GetLevel(0).GetNumVertices();
    for (int i = 0; i < offset; ++i) std::copy_n(cage[i], 3, points[i].xyz);
    Far::PrimvarRefinerReal<double> primvars(ref);
    for (int l = 1; l < ref.GetNumLevels(); ++l) {
        Point *dst = points.data() + offset;
        primvars.Interpolate(l, dst - ref.GetLevel(l - 1).GetNumVertices(), dst);
        offset += ref.GetLevel(l).GetNumVertices();
    }
    if (auto local = table->GetLocalPointStencilTable<double>()) {
        local->UpdateValues(points.data(), points.data() + total);
    }
    Far::PatchMap map(*table);
    for (int i = 0; i < count; ++i) {
        auto &s = samples[i];
        auto handle = map.FindPatch(int(s[0]), s[1], s[2]);
        if (!handle) return false;
        auto ids = table->GetPatchVertices(*handle);
        double weights[20]; // Catmark regular (16) or Gregory basis (20)
        if (ids.size() > 20) return false;
        table->EvaluateBasis(*handle, s[1], s[2], weights);
        Point result{};
        for (int j = 0; j < ids.size(); ++j) result.AddWithWeight(points[ids[j]], weights[j]);
        std::copy_n(result.xyz, 3, s);
    }
    return true;
}

// Uniform refinement keeps the orientation of child quads. A non-quad
// starts a separate Ptex domain at each of its first-level children.
int quadrant(double u, double v) {
    return v < 0.5 ? (u < 0.5 ? 0 : 1) : (u < 0.5 ? 3 : 2);
}

bool uniform(Far::TopologyRefiner &ref, int levels, Triple const *cage,
             Triple *samples, int count) {
    ref.RefineUniform(Far::TopologyRefiner::UniformOptions(levels));
    auto const &base = ref.GetLevel(0);
    struct Domain { int level, face; };
    std::vector<Domain> domains;
    for (int f = 0; f < base.GetNumFaces(); ++f) {
        auto children = base.GetFaceChildFaces(f);
        if (children.size() == 4) {
            domains.push_back({0, f});
        } else {
            for (int child : children) domains.push_back({1, child});
        }
    }

    std::vector<Point> points(base.GetNumVertices());
    for (int i = 0; i < base.GetNumVertices(); ++i) std::copy_n(cage[i], 3, points[i].xyz);
    Far::PrimvarRefinerReal<double> primvars(ref);
    for (int l = 1; l < levels; ++l) {
        std::vector<Point> next(ref.GetLevel(l).GetNumVertices());
        primvars.Interpolate(l, points, next);
        points.swap(next);
    }
    // Map Far vertex IDs to output rows. Check the bijection before writing
    // any points, as the buffer still contains the sample coordinates.
    if (ref.GetLevel(levels).GetNumVertices() != count) return false;
    struct Output {
        Triple *samples;
        std::vector<int> rows;
        Vertex<Triple &> operator[](int id) { return {samples[rows[id]]}; }
    } output{samples, std::vector<int>(count, -1)};
    for (int i = 0; i < count; ++i) {
        auto &s = samples[i];
        auto [level, face] = domains.at(int(s[0]));
        double u = s[1], v = s[2];
        for (; level < levels; ++level) {
            face = ref.GetLevel(level).GetFaceChildFaces(face)[quadrant(u, v)];
            u = u * 2 - (u >= 0.5);
            v = v * 2 - (v >= 0.5);
        }
        int id = ref.GetLevel(levels).GetFaceVertices(face)[quadrant(u, v)];
        if (output.rows.at(id) != -1) return false;
        output.rows[id] = i;
    }
    primvars.Interpolate(levels, points, output);
    return true;
}
} // namespace

extern "C" int mw_subdiv_evaluate(
    int vertices, Triple const *cage, int faces, int const *sizes, int const *indices,
    int creases, int const *pairs, float const *weights, int levels, bool corners,
    bool on_limit, int count, Triple *samples) noexcept try {
    Far::TopologyDescriptor desc;
    desc.numVertices = vertices;
    desc.numFaces = faces;
    desc.numVertsPerFace = sizes;
    desc.vertIndicesPerFace = indices;
    desc.numCreases = creases;
    desc.creaseVertexIndexPairs = pairs;
    desc.creaseWeights = weights;
    Sdc::Options scheme;
    scheme.SetVtxBoundaryInterpolation(corners ? Sdc::Options::VTX_BOUNDARY_EDGE_AND_CORNER
                                               : Sdc::Options::VTX_BOUNDARY_EDGE_ONLY);
    using Factory = Far::TopologyRefinerFactory<Far::TopologyDescriptor>;
    std::unique_ptr<Far::TopologyRefiner> ref(Factory::Create(desc, {Sdc::SCHEME_CATMARK, scheme}));
    if (!ref) return 1;
    for (int v = 0; v < vertices; ++v) {
        if (ref->GetLevel(0).IsVertexNonManifold(v)) return 2;
    }
    bool ok = on_limit ? limit(*ref, cage, samples, count)
                       : uniform(*ref, levels, cage, samples, count);
    return ok ? 0 : 3;
} catch (...) {
    return 4;
}
