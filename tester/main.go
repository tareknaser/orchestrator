package main

import (
	"flag"
	"fmt"
	"os"
)

func main() {
	url := flag.String("url", "http://localhost:8080", "Orchestrator base URL")
	flag.Parse()

	fmt.Println()
	fmt.Println("\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501")
	fmt.Println("\U0001f9ea ORCHESTRATOR TEST SUITE")
	fmt.Println("\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501")
	fmt.Println()

	runner := NewTestRunner(*url)

	runner.Run("Create session", testCreateSession)
	runner.Run("Get session", testGetSession)
	runner.Run("Delete session", testDeleteSession)
	runner.Run("404 on missing session", testMissingSession)
	runner.Run("Concurrent sessions (10 parallel)", testConcurrentSessions)
	runner.Run("Session TTL expiration (60s)", testSessionTTL)
	runner.Run("Worker failure recovery", testWorkerRecovery)

	runner.Report()

	if runner.Failed > 0 {
		os.Exit(1)
	}
}
