# 0010 · Measure runs in the host process

16 December 2026 · Status: Accepted

An elapsed time alone cannot distinguish recalculation from reuse or show the memory cost of a run.

Expose JSON statistics with a process memory high-water mark, timings for visited operations and the source of each result. Count disk and memory hits separately from computed results in the operation trace.

Hosts can compare cold and warm runs. A process peak includes earlier work in a persistent host, so independent peak measurements require fresh processes.
