See [`NOTES.md`](NOTES.md) for details on the design and implementation of this project.

```sh
# Build the orchestrator
cd orchestrator && cargo build --release && cd ..

# Build the tester
cd tester && go build -o tester . && cd ..

# Start the orchestrator (spawns 15 workers by default)
./orchestrator/target/release/orchestrator --binary-path ./steel-browser

# In another terminal, run the test suite (~65s due to TTL test)
./tester/tester --url http://localhost:8080
```
