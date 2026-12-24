package sched

import "time"

type Task struct{ Name string }

func (t *Task) Label() string               { return "task:" + t.Name }
func (t *Task) Backoff(n int) time.Duration { return time.Duration(n*n) * time.Second }
