package queue2

type Upload struct {
	Job
	MaxRetries int
}
type Resize struct{ Job }
type Purge struct{ Job }

func (u *Upload) Allowed(n int) bool { return n < u.MaxRetries }
func (r *Resize) Rank() int          { return r.Priority }
func (p *Purge) Rank() int           { return p.Priority + 1 }
