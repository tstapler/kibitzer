package etl

type Job struct {
	Status string
	Done   int
	Total  int
}

func (j *Job) Start()            { j.Status = "running" }
func (j *Job) Progress() float64 { return float64(j.Done) / float64(j.Total) }
func (j *Job) Finish()           { j.Status = "done" }
