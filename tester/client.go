package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"time"
)

type SessionResponse struct {
	ID        string          `json:"id"`
	CreatedAt json.RawMessage `json:"created_at"`
	Data      json.RawMessage `json:"data"`
}

type Client struct {
	baseURL    string
	httpClient *http.Client
}

func NewClient(baseURL string) *Client {
	return &Client{
		baseURL:    baseURL,
		httpClient: &http.Client{Timeout: 10 * time.Second},
	}
}

func (c *Client) CreateSession(data map[string]interface{}) (*SessionResponse, int, error) {
	body, err := json.Marshal(data)
	if err != nil {
		return nil, 0, fmt.Errorf("marshal error: %w", err)
	}

	resp, err := c.httpClient.Post(
		c.baseURL+"/sessions",
		"application/json",
		bytes.NewReader(body),
	)
	if err != nil {
		return nil, 0, fmt.Errorf("request error: %w", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode != http.StatusOK {
		respBody, _ := io.ReadAll(resp.Body)
		return nil, resp.StatusCode, fmt.Errorf("status %d: %s", resp.StatusCode, string(respBody))
	}

	var session SessionResponse
	if err := json.NewDecoder(resp.Body).Decode(&session); err != nil {
		return nil, resp.StatusCode, fmt.Errorf("decode error: %w", err)
	}

	return &session, resp.StatusCode, nil
}

func (c *Client) GetSession(id string) (*SessionResponse, int, error) {
	resp, err := c.httpClient.Get(c.baseURL + "/sessions/" + id)
	if err != nil {
		return nil, 0, fmt.Errorf("request error: %w", err)
	}
	defer resp.Body.Close()

	if resp.StatusCode == http.StatusNotFound {
		return nil, resp.StatusCode, nil
	}

	if resp.StatusCode != http.StatusOK {
		respBody, _ := io.ReadAll(resp.Body)
		return nil, resp.StatusCode, fmt.Errorf("status %d: %s", resp.StatusCode, string(respBody))
	}

	var session SessionResponse
	if err := json.NewDecoder(resp.Body).Decode(&session); err != nil {
		return nil, resp.StatusCode, fmt.Errorf("decode error: %w", err)
	}

	return &session, resp.StatusCode, nil
}

func (c *Client) DeleteSession(id string) (int, error) {
	req, err := http.NewRequest(http.MethodDelete, c.baseURL+"/sessions/"+id, nil)
	if err != nil {
		return 0, fmt.Errorf("request create error: %w", err)
	}

	resp, err := c.httpClient.Do(req)
	if err != nil {
		return 0, fmt.Errorf("request error: %w", err)
	}
	defer resp.Body.Close()

	return resp.StatusCode, nil
}
