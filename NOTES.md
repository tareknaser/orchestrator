# Steel Browser Orchestrator

## Summary

The orchestrator is a Rust HTTP server (axum + tokio) that manages a pool of `steel-browser` worker processes. Each worker can only hold one session at a time, so the orchestrator sits in front of them and handles routing/ pooling/ failure recovery/ sesion TTL.

my main approach:

- I keep a `HashMap<session_id, SessionEntry>` that tracks which worker holds each session. When a `POST /sessions` comes in, I find an available worker (healthy and not holding a session) then reserve it and forward the request to store the mapping. GET and DELETE just look up the map to route to the right worker.

- Workers are spawned as child processes with unique ports. I monitor them in two ways: HTTP health checks every 5 seconds and OS-level process liveness checks using `try_wait()` on the child handles. the combination seems to catch most failure modes (a worker that crashes gets detected by `try_wait()` and one that hangs eventually fails enough health checks)

- When a worker fails during a request, I kill it then restart it and recycle the port. For `POST /sessions` I retry on up to 3 different workers which helps when a worker happens to go down right as you're trying to use it. For `GET` there's no retry since the session is pinned to one worker — the client gets a 502. For `DELETE`, if the worker is unreachable I still return 204 since the session is effectively gone either way.

- A background reaper task runs every 5 seconds and checks each session's `last_accessed` timestamp. Anything idle for more than 60 seconds gets cleaned up from the map and a fire-and-forget DELETE goes to the worker to free it up.

- When all workers are occupied I just return 503 immediately rather than queueing. This felt like the simpler approach (the client can decide whether to retry or back off)

## Production gaps

I can think of a few things that would probably break under real load or in a production setting:

- The orchestrator is a single process. If it crashes then all session routing info is gone. You'd want multiple instances behind a load balancer with shared state in something like Redis.

- All state is in-memory. A crash loses everything. You'd either need persistent state or a way to reconstruct it by querying workers for their current status.

- There's no auth or rate limiting. Anyone can create sessions and exhaust the pool. Production would need quotas at minimum.

- Port allocation is just sequential from a base port. If those ports happen to be in use, workers fail to start. Dynamic port allocation or container networking is more robust.

- Logging is there but there's no real observability (no Prometheus/ distributed tracing/ alerting)

- When a worker dies, its session is just lost. Ideally you'd want some kind of session migration or snapshot/restore

## Improvements

With more time, I'd probably:

- Add some kind of request queue with backpressure instead of rejecting immediately on 503. Something like a bounded wait of a few seconds to match requests to workers as they become available. Not sure what the right timeout would be without testing under load though.

- Look into pre-spawning a warm pool of extra workers so new sessions don't have to wait during worker restarts. This trades memory for latency which seems worth it.

- Add WebSocket/SSE proxying if browser sessions need bidirectional communication. The orchestrator would need to maintain long-lived connections and proxy them to the right worker.

- Track per-worker request latency and start routing away from slow workers before they fully fail. Some kind of circuit breaker pattern might work here.

- Write integration tests for nastier edge cases

## Scaling

If workers needed to be distributed across multiple regions, I'd probably look into:

- Replacing the static port allocation with a service registry like Consul or etcd (or just Kubernetes service discovery). Workers would register themselves on startup and deregister on shutdown. The current approach of hardcoded sequential ports obviously won't work across machines.

- Using consistent hashing to route sessions to workers. This should distribute load more evenly and minimize disruption when workers are added or removed though I haven't implemented this before so there might be problems I'm not seeing.

- Routing sessions to workers in the same region as the client (probably via anycast or DNS-based routing). Cross-region round trips would add too much latency for browser automation.

- Running one orchestrator per region with its own local worker pool then having a global router direct clients to the nearest one. Cross-region session migration would only be needed for failover which keeps things simpler.

- Auto-scaling based on worker utilization. Kubernetes HPA could probably handle this or a custom autoscaler if the scaling patterns are unusual.

## Trade-offs

I optimized for simplicity. it's a single binary with no external dependencies which makes it easy to run and reason about. The cost is that all state is in-memory

I went with fast failover (workers get restarted immediately when they fail). This uses a bit more resources (extra workers as buffer) but keeps things responsive.

I prioritized correctness with strict session-to-worker binding. The downside is that if a worker dies then its session is just gone. There's no migration or recovery for in-flight sessions.

I chose low latency by returning 503 immediately when no workers are available rather than queueing. This sacrifices throughput (requests get rejected instead of waiting) but the behavior is predictable.

Port allocation is simple and sequential which is predictable but makes it harder to add workers dynamically. For this task it seemed like the right tradeoff.
