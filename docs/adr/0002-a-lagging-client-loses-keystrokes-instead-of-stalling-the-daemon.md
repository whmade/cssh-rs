# A lagging client loses keystrokes instead of stalling the daemon

The daemon encodes each keystroke once and fans it out to every client's
pipe-server task over a single tokio `broadcast` channel holding
`SENDER_CAPACITY` frames. A task that falls more than that many frames
behind receives `RecvError::Lagged`: it logs the skipped count at debug
level (the error can fire repeatedly under load), checks that its pipe is
still alive, and resumes from the oldest frame still buffered. The
keystrokes it skipped never reach that client's `ssh`.

We accept that loss so that one slow or stuck client can neither block
the daemon's console input loop nor hold back the other clients, and so
that a lagging task keeps its client connected instead of exiting. With
a capacity of 2^20 frames, a client lags only under sustained input far
beyond typing speed.

## Considered Options

- One bounded `mpsc` channel per client, with backpressure: no keystroke
  is lost, but the slowest client throttles the daemon's input loop and
  with it every other client.
- End a lagging client's pipe-server task: no silent loss, but a
  transient stall would end that client's SSH session.
