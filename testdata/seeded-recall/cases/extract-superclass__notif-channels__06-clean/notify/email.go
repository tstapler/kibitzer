package notify

type EmailChan struct {
	Chan
	SMTP string
}

func (e *EmailChan) Send(msg string) string { return e.SMTP + ":" + msg }
