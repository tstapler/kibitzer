package sched

type Task struct{ Name string }

func (t *Task) Label() string { return "task:" + t.Name }
