package notify

type SMSChan struct {
	Chan
	Gateway string
}

func (s *SMSChan) Send(msg string) string { return s.Gateway + ":" + msg }
