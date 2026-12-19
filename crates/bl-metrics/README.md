# bl-metrics — what the audio thread may report

The audio thread can't allocate, lock or do I/O, so it reports through the
`rt_*` functions only: atomic counters (load, xruns, per-track time) and a
fixed-size lock-free event ring. A background thread drains the ring into
rotating log files (14 days) and the Diagnostics panel's recent lines. If the
ring is full, events are dropped and counted, never blocked on.
