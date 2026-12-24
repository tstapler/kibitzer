package notify

type SMSChan struct {
	Enabled bool
	Retries int
	Gateway string
}

func (s *SMSChan) Attempt() bool          { s.Retries++; return s.Enabled && s.Retries < 4 }
func (s *SMSChan) Send(msg string) string { return s.Gateway + ":" + msg }
