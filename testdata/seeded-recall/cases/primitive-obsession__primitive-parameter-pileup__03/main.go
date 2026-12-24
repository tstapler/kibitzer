package mailer

import "strings"

func SendMail(from, to, subject, body string) string {
	var b strings.Builder
	b.WriteString("From: " + from + "\r\n")
	b.WriteString("To: " + to + "\r\n")
	b.WriteString("Subject: " + subject + "\r\n\r\n")
	b.WriteString(body)
	return b.String()
}
