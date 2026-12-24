package queue2

type Job struct {
	ID         int
	Priority   int
	MaxRetries int
}
