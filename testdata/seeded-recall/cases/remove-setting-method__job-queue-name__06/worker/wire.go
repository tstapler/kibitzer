package worker

func New(q string, f func()) *Job {
	j := &Job{run: f}
	j.SetQueue(q)
	return j
}
