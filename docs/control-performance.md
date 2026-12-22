# Control latency and compact toolbar repaints

**Put gimbal stops ahead of state refreshes.** In a two-client simulation, a tracking search delayed the other client’s stop write by **6.12 s** with no injected transport delay. Handle failed moves first, then let releases interrupt snapshots and tracking waits.

The prototypes below ran in a disposable copy. The [preview and capture changes](performance.md) are independent of these proposals.

Tests ran in a disposable copy of [`81ff11d`](https://github.com/GimbalDesk/open-360-link/commit/81ff11de36088f4f8ed6c19ec9403add53bd7595) on arm64 macOS 15.7.1 with Rust 1.99.1 in the test profile. A synthetic Link 2 used the [hardware code path][branch] with no camera or microphone. The fixture timestamped [reads][wait2] and [writes][wait] just before nusb and returned fixed positive lengths and zero-filled data. USB latency, motor response and native power use remain unmeasured.

## 1. Let the server act on stops sooner

[Press and release][arrows] share a WebSocket. The [server][socket] sends a full reply before reading release or disconnect. During a relative move, both [controller][lock] and [motion owner][owner] locks span the snapshot.

After the initial snapshot, the loopback client queued a speed-7 pan and stop together. Times below are median / p95 milliseconds from sending release over 21 pairs after one warmup. Injected sleeps include length queries and can overrun.

| Sleep per request | [Stop write][move] started | Both replies decoded |
| --- | --- | --- |
| None | 0.20 / 0.27 | 0.62 / 0.74 |
| 1 ms | 84.92 / 87.50 | 167.23 / 171.07 |
| 2 ms | 164.80 / 169.00 | 324.29 / 328.86 |

Of 130 requests per pair, 64 fell between XU1 `0x16` writes. The move snapshot accounted for 63 and the stop’s length query for one.

- **Handle uncertain writes first.** A failed move through `POST /api/ptz` also left 64 requests before the safety stop. A prototype sent the stop under the controller lock before collecting error state. This left just one length query before the stop write. Both versions returned 502 with state and rejected an invalid direction with 400 and no motion write.
- **Separate socket input from replies.** Client A released just after client B’s first [AutoTracking][mode] poll with no target. All 29 remaining [polls and 200 ms waits][timing] ran before stop. Use a bounded reader queue with reserved space for stops. Have one camera worker service stops and owner disconnects between independent reads. Schedule each poll separately so the worker stays available during waits.
- **Preserve ordering.** Keep each move ahead of its stop, serialize ownership changes with writes and restart interrupted snapshots to avoid mixing states. Keep [one reply per command and error state][api]. Extend the [two-client test][clients] with early release and a blocked reply writer. Assert stop bytes `00 01 00 01` before the next optional read and no stop on stale disconnect.

## 2. Reduce synchronous USB work

The [33 snapshot getters][snapshot] issued 36 current reads, 26 length queries and one write. [Device info][info] needed a separate serial read on blank data. [PTZ version][ptz] wrote a request and read position and zoom, which the snapshot then read again. [Forbidden areas][forbidden] queried length twice because the transport also sizes [extension reads][read] and [writes][write].

| Link 2 fixture | Requests |
| --- | --- |
| [Initial desktop control reads][startup] with [writes blocked][guard] | 43 |
| [Manual mode and position refresh][sync] | 4 |
| Relative move or stop | 2 |
| [Desktop brightness][actuate] or [zoom][zoom] write | 1 |
| [Remote brightness][image] with [range validation][brightness] and reply | 5 + 63 |

Reuse raw position and zoom within one snapshot before rounding the PTZ summary. Make the [parallel HTTP startup fetch][initial] a fallback for a missing socket snapshot. A prototype caching positive lengths by unit and selector per open transport reduced snapshot requests from **63 to 60 cold and 37 warm**, with identical JSON and non-length traces. Check length stability across firmware versions. Invalidate on transport errors, format changes and [Linux device reopen][timeout]. Never replay an uncertain motion write.

The [UI][stop] stops [120 ms nudges][nudge]. Injecting a 160 ms zoom stall 20 ms into a nudge delayed the stop write **69 ms past its deadline** (median of five). [Periodic sync][sync] already skips movement. Defer unrelated writes, coalesce only superseded absolute settings and keep the [final drag target][drag]. Replace the [30 ms tracking sleep][tracking] with a cancellable timer. Even a dedicated worker must finish in-flight transfers. The [1,500 ms nusb timeout][timeout] applies per transfer.

## 3. Slow only idle toolbar polling

[Preview polling][prev] follows the requested frame rate even when [toolbar mode][app] draws [controls][toolbar] without video. A prototype requested 250 ms only for a live toolbar outside recording and setup, preserving earlier deadlines.

| Requested fps | Baseline passes | Prototype passes | Process CPU ms, baseline → prototype |
| --- | --- | --- | --- |
| 30 | 83 | 12 | 79 → 12 |
| 60 | 154 | 12 | 151 → 9 |

Medians cover three 3-second headless runs per setting after eight warmup passes, reversing order on the middle run. The harness ran app logic and egui UI on a [static live fixture][fixture] without input or audio, followed root repaint delays up to 60 passes/s and measured CPU via `clock()`. Every run had five simulated syncs and zero preview renders. With the stalled zoom, stop was still 67 ms late.

Keep a status timer because the [500 ms hardware sync][sync] has no independent wakeup. Verify [80 ms hold repeats][repeat], nudge deadlines, tracking, global hotkeys, recording timer, [microphone level][meter], capture failure and return to full preview. On macOS, Windows and Linux, measure native wakeups, CPU, USB request p50/p95 and time from release to physical stop.

[branch]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L92-L94
[wait2]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/transport.rs#L739-L767
[wait]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/transport.rs#L639-L665
[arrows]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/remote.html#L406-L430
[socket]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L774-L822
[lock]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L611-L637
[owner]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L664-L714
[move]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L688-L711
[timing]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L821-L853
[mode]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L408-L420
[api]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/docs/development.md#L193
[clients]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/tests/server_integration.rs#L72-L120
[snapshot]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L125-L177
[info]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L498-L530
[ptz]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L541-L570
[forbidden]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L1740-L1751
[read]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/transport.rs#L672-L691
[write]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/transport.rs#L568-L592
[startup]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/startup.rs#L140-L159
[guard]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/startup.rs#L67-L104
[sync]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/main.rs#L973-L1007
[actuate]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/right_panel.rs#L719-L743
[zoom]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/state.rs#L450-L465
[image]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/lib.rs#L436-L450
[brightness]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/controller.rs#L96-L131
[initial]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-server/src/remote.html#L575-L580
[timeout]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-protocol/src/transport.rs#L520-L554
[nudge]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/framing.rs#L24-L48
[stop]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/main.rs#L883-L905
[drag]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/framing.rs#L221-L232
[tracking]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/main.rs#L918-L965
[prev]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/main.rs#L849-L865
[app]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/main.rs#L1010-L1031
[toolbar]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/compact.rs#L108-L215
[fixture]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/video_engine.rs#L459-L472
[repeat]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/compact.rs#L291-L323
[meter]: https://github.com/GimbalDesk/open-360-link/blob/81ff11de36088f4f8ed6c19ec9403add53bd7595/crates/open-360-link-gui/src/workspace.rs#L388-L424
