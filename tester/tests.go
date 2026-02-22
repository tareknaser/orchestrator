package main

import (
	"fmt"
	"net/http"
	"sync"
	"time"
)

func testCreateSession(c *Client) error {
	resp, status, err := c.CreateSession(map[string]interface{}{"user": "test-create"})
	if err != nil {
		return err
	}
	if status != http.StatusOK {
		return fmt.Errorf("expected 200, got %d", status)
	}
	if resp.ID == "" {
		return fmt.Errorf("session ID is empty")
	}
	// Clean up
	c.DeleteSession(resp.ID)
	return nil
}

func testGetSession(c *Client) error {
	created, _, err := c.CreateSession(map[string]interface{}{"user": "test-get"})
	if err != nil {
		return fmt.Errorf("create failed: %w", err)
	}

	got, status, err := c.GetSession(created.ID)
	if err != nil {
		return fmt.Errorf("get failed: %w", err)
	}
	if status != http.StatusOK {
		return fmt.Errorf("expected 200, got %d", status)
	}
	if got.ID != created.ID {
		return fmt.Errorf("ID mismatch: expected %s, got %s", created.ID, got.ID)
	}

	c.DeleteSession(created.ID)
	return nil
}

func testDeleteSession(c *Client) error {
	created, _, err := c.CreateSession(map[string]interface{}{"user": "test-delete"})
	if err != nil {
		return fmt.Errorf("create failed: %w", err)
	}

	status, err := c.DeleteSession(created.ID)
	if err != nil {
		return fmt.Errorf("delete failed: %w", err)
	}
	if status != http.StatusNoContent {
		return fmt.Errorf("expected 204, got %d", status)
	}

	// Verify it's gone
	_, getStatus, _ := c.GetSession(created.ID)
	if getStatus != http.StatusNotFound {
		return fmt.Errorf("expected 404 after delete, got %d", getStatus)
	}

	return nil
}

func testMissingSession(c *Client) error {
	_, status, _ := c.GetSession("nonexistent-session-id-12345")
	if status != http.StatusNotFound {
		return fmt.Errorf("expected 404, got %d", status)
	}
	return nil
}

func testConcurrentSessions(c *Client) error {
	const n = 10

	type result struct {
		resp *SessionResponse
		err  error
	}

	var mu sync.Mutex
	results := make([]result, n)
	var wg sync.WaitGroup

	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			// Retry up to 3 times on 503 (no available workers)
			var resp *SessionResponse
			var err error
			for attempt := 0; attempt < 3; attempt++ {
				resp, _, err = c.CreateSession(map[string]interface{}{
					"user": fmt.Sprintf("concurrent-%d", idx),
				})
				if err == nil {
					break
				}
				time.Sleep(time.Duration(attempt+1) * time.Second)
			}
			mu.Lock()
			results[idx] = result{resp, err}
			mu.Unlock()
		}(i)
	}

	wg.Wait()

	var sessions []*SessionResponse
	for i, r := range results {
		if r.err != nil {
			return fmt.Errorf("concurrent create %d failed: %v", i, r.err)
		}
		sessions = append(sessions, r.resp)
	}

	// Verify uniqueness
	ids := make(map[string]bool)
	for _, s := range sessions {
		if ids[s.ID] {
			return fmt.Errorf("duplicate session ID: %s", s.ID)
		}
		ids[s.ID] = true
	}

	// Verify all are retrievable
	for _, s := range sessions {
		_, status, err := c.GetSession(s.ID)
		if err != nil {
			return fmt.Errorf("get session %s failed: %v", s.ID, err)
		}
		if status != http.StatusOK {
			return fmt.Errorf("session %s not found (status %d)", s.ID, status)
		}
	}

	// Clean up
	for _, s := range sessions {
		c.DeleteSession(s.ID)
	}

	return nil
}

func testSessionTTL(c *Client) error {
	resp, _, err := c.CreateSession(map[string]interface{}{"user": "test-ttl"})
	if err != nil {
		return fmt.Errorf("create failed: %w", err)
	}

	// Verify it exists
	_, status, _ := c.GetSession(resp.ID)
	if status != http.StatusOK {
		return fmt.Errorf("session should exist initially, got %d", status)
	}

	// Wait for TTL + buffer
	fmt.Print(" (waiting 65s)")
	time.Sleep(65 * time.Second)

	// Should be expired
	_, status, _ = c.GetSession(resp.ID)
	if status != http.StatusNotFound {
		return fmt.Errorf("expected 404 after TTL, got %d", status)
	}

	return nil
}

func testWorkerRecovery(c *Client) error {
	// Create a session, then GET it to confirm the worker is serving it
	resp1, status, err := c.CreateSession(map[string]interface{}{"user": "recovery-1"})
	if err != nil {
		return fmt.Errorf("initial create failed: %w", err)
	}
	if status != http.StatusOK {
		return fmt.Errorf("initial create status %d", status)
	}

	_, status, err = c.GetSession(resp1.ID)
	if err != nil || status != http.StatusOK {
		return fmt.Errorf("initial get failed: status %d, err %v", status, err)
	}

	// Delete the session to free that worker slot
	c.DeleteSession(resp1.ID)

	// Verify the deleted session returns 404
	_, status, _ = c.GetSession(resp1.ID)
	if status != http.StatusNotFound {
		return fmt.Errorf("expected 404 after delete, got %d", status)
	}

	// Now rapidly create and delete several sessions to stress worker recycling.
	// This exercises the orchestrator's ability to reassign freed workers promptly.
	for i := 0; i < 5; i++ {
		r, st, err := c.CreateSession(map[string]interface{}{
			"user": fmt.Sprintf("recovery-cycle-%d", i),
		})
		if err != nil {
			return fmt.Errorf("cycle %d create failed: %w", i, err)
		}
		if st != http.StatusOK {
			return fmt.Errorf("cycle %d create status %d", i, st)
		}

		// Verify the session is accessible
		_, st, err = c.GetSession(r.ID)
		if err != nil || st != http.StatusOK {
			return fmt.Errorf("cycle %d get failed: status %d, err %v", i, st, err)
		}

		c.DeleteSession(r.ID)
	}

	// Final create after all the churn — worker pool should still be healthy
	resp2, status, err := c.CreateSession(map[string]interface{}{"user": "recovery-final"})
	if err != nil {
		return fmt.Errorf("final create failed: %w", err)
	}
	if status != http.StatusOK {
		return fmt.Errorf("final create status %d", status)
	}

	_, status, _ = c.GetSession(resp2.ID)
	if status != http.StatusOK {
		return fmt.Errorf("final session not accessible, got %d", status)
	}

	c.DeleteSession(resp2.ID)
	return nil
}
