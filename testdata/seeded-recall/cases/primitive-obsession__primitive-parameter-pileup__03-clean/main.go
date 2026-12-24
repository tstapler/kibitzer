package mailer

import "strings"

type Address string

type Message struct {
	From, To Address
	Subject  string
	Body     string
}

func Render(m Message) string {
	var b strings.Builder
	b.WriteString("From: " + string(m.From) + "\r\n")
	b.WriteString("To: " + string(m.To) + "\r\n")
	b.WriteString("Subject: " + m.Subject + "\r\n\r\n")
	b.WriteString(m.Body)
	return b.String()
}
