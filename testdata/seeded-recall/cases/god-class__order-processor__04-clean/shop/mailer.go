package shop

type Mailer struct {
	smtpHost, from string
	sent           []string
}

func (m *Mailer) Email(to, body string) { m.sent = append(m.sent, m.from+">"+to+":"+body) }
func (m *Mailer) Receipt(to string)     { m.Email(to, "total") }
func (m *Mailer) Outbox() int           { return len(m.sent) }
