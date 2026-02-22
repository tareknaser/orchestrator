package main

import "fmt"

type TestResult struct {
	Name   string
	Passed bool
	Error  string
}

type TestRunner struct {
	BaseURL string
	Results []TestResult
	Passed  int
	Failed  int
	client  *Client
}

func NewTestRunner(baseURL string) *TestRunner {
	return &TestRunner{
		BaseURL: baseURL,
		client:  NewClient(baseURL),
	}
}

func (r *TestRunner) Run(name string, fn func(*Client) error) {
	err := fn(r.client)
	if err == nil {
		fmt.Printf("\u2713 %s\n", name)
		r.Results = append(r.Results, TestResult{Name: name, Passed: true})
		r.Passed++
	} else {
		fmt.Printf("\u2717 %s -- %s\n", name, err.Error())
		r.Results = append(r.Results, TestResult{Name: name, Passed: false, Error: err.Error()})
		r.Failed++
	}
}

func (r *TestRunner) Report() {
	total := r.Passed + r.Failed
	fmt.Println()
	fmt.Println("\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501")
	fmt.Printf("\U0001f4ca RESULTS: %d/%d passed\n", r.Passed, total)
	fmt.Println("\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501\u2501")
}
