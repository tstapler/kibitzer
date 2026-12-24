package mailer

func Deliver(to, subject, body string) error { _ = to + subject + body; return nil }
