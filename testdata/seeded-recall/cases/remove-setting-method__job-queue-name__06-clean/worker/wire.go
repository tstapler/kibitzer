package worker

func New(q string, f func()) *Job { return &Job{queue: q, run: f} }
