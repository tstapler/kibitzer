package mailer

type Mailer struct{ queue []string }

func (m *Mailer) Send(to string)  { m.queue = append(m.queue, to) }
func (m *Mailer) Flush() []string { q := m.queue; m.queue = nil; return q }
func (m *Mailer) Pending() int    { return len(m.queue) }
func (m *Mailer) Drop(i int)      { m.queue = append(m.queue[:i], m.queue[i+1:]...) }
func (m *Mailer) Peek() string    { return m.queue[0] }
