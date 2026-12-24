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

func (s *Stats) logf(format string, args ...any) {
	s.Log = append(s.Log, fmt.Sprintf(format, args...))
}

func Tick(now time.Time, queue []*Job, maxAttempts, budget int) ([]*Job, Stats) {
	var st Stats
	live := dropExpired(now, queue, &st)
	orderByPriority(live)
	var remaining []*Job
	for _, j := range live {
		if j.Due.After(now) || budget <= 0 {
			remaining = append(remaining, j)
			continue
		}
		budget--
		if requeue := runOne(now, j, maxAttempts, &st); requeue {
			remaining = append(remaining, j)
		}
	}
	summarize(&st)
	return remaining, st
}

func dropExpired(now time.Time, queue []*Job, st *Stats) []*Job {
	var live []*Job
	for _, j := range queue {
		if !j.Deadline.IsZero() && now.After(j.Deadline) {
			st.Expired++
			st.logf("expired %s", j.ID)
			continue
		}
		live = append(live, j)
	}
	return live
}

func orderByPriority(jobs []*Job) {
	sort.SliceStable(jobs, func(a, b int) bool {
		if jobs[a].Priority != jobs[b].Priority {
			return jobs[a].Priority > jobs[b].Priority
		}
		return jobs[a].Due.Before(jobs[b].Due)
	})
}

func runOne(now time.Time, j *Job, maxAttempts int, st *Stats) (requeue bool) {
	j.Attempts++
	err := j.Run()
	if err == nil {
		st.Ran++
		st.logf("ran %s", j.ID)
		return false
	}
	if j.Attempts >= maxAttempts {
		st.Failed++
		st.logf("gave up on %s: %v", j.ID, err)
		return false
	}
	backoff := time.Duration(1<<uint(j.Attempts)) * time.Second
	j.Due = now.Add(backoff)
	st.Retried++
	st.logf("retry %s in %s", j.ID, backoff)
	return true
}

func summarize(st *Stats) {
	if st.Failed > 0 {
		st.logf("%d jobs failed permanently", st.Failed)
	}
	if st.Expired > 0 {
		st.logf("%d jobs expired", st.Expired)
	}
}
