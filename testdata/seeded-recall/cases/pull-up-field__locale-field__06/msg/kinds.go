package msg

type EmailMsg struct {
	Base
	Locale  string
	Subject string
}

type PushMsg struct {
	Base
	Locale string
	Badge  int
}

func (e *EmailMsg) Lang() string { return e.Locale }
func (p *PushMsg) Lang() string  { return p.Locale }
