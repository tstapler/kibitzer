package scheduler

import (
	"fmt"
	"sort"
	"time"
)

type Job struct {
	ID       string
	Priority int
	Due      time.Time
	Attempts int
	Deadline time.Time
	Run      func() error
}

type Stats struct {
	Ran, Failed, Expired, Retried int
	Log                           []string
}

func Tick(now time.Time, queue []*Job, maxAttempts, budget int) ([]*Job, Stats) {
	var st Stats
	var live []*Job
	for _, j := range queue {
		if !j.Deadline.IsZero() && now.After(j.Deadline) {
			st.Expired++
			st.Log = append(st.Log, fmt.Sprintf("expired %s", j.ID))
			continue
		}
		live = append(live, j)
	}
	sort.SliceStable(live, func(a, b int) bool {
		if live[a].Priority != live[b].Priority {
			return live[a].Priority > live[b].Priority
		}
		return live[a].Due.Before(live[b].Due)
	})
	var remaining []*Job
	for _, j := range live {
		if j.Due.After(now) {
			remaining = append(remaining, j)
			continue
		}
		if budget <= 0 {
			remaining = append(remaining, j)
			continue
		}
		budget--
		j.Attempts++
		err := j.Run()
		if err == nil {
			st.Ran++
			st.Log = append(st.Log, fmt.Sprintf("ran %s", j.ID))
			continue
		}
		if j.Attempts >= maxAttempts {
			st.Failed++
			st.Log = append(st.Log, fmt.Sprintf("gave up on %s: %v", j.ID, err))
			continue
		}
		backoff := time.Duration(1<<uint(j.Attempts)) * time.Second
		j.Due = now.Add(backoff)
		st.Retried++
		st.Log = append(st.Log, fmt.Sprintf("retry %s in %s", j.ID, backoff))
		remaining = append(remaining, j)
	}
	if st.Failed > 0 {
		st.Log = append(st.Log, fmt.Sprintf("%d jobs failed permanently", st.Failed))
	}
	if st.Expired > 0 {
		st.Log = append(st.Log, fmt.Sprintf("%d jobs expired", st.Expired))
	}
	return remaining, st
}
