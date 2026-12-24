package notifier

import "m/mailer"

type Notifier struct{ M *mailer.Mailer }

func (n *Notifier) Alert(to string) {
	n.M.Send(to)
	n.M.Send("audit@example.com")
}
