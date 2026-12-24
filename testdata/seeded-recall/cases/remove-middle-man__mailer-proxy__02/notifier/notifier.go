package notifier

import "m/mailer"

type Notifier struct{ m *mailer.Mailer }

func (n *Notifier) Send(to string)  { n.m.Send(to) }
func (n *Notifier) Flush() []string { return n.m.Flush() }
func (n *Notifier) Pending() int    { return n.m.Pending() }
func (n *Notifier) Drop(i int)      { n.m.Drop(i) }
func (n *Notifier) Peek() string    { return n.m.Peek() }
