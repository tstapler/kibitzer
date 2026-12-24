package notify

type EmailChan struct {
	Enabled bool
	Retries int
	SMTP    string
}

func (e *EmailChan) Attempt() bool          { e.Retries++; return e.Enabled && e.Retries < 4 }
func (e *EmailChan) Send(msg string) string { return e.SMTP + ":" + msg }
