package worker

type Job struct {
	queue string
	run   func()
}

func (j *Job) Queue() string { return j.queue }
func (j *Job) Exec()         { j.run() }
