package notify

type Prefs struct {
	Email    bool
	Muted    bool
	QuietNow bool
}

type Event struct {
	Urgent  bool
	Subject string
}

// MaybeSend queues an email for the event when the user wants one.
func MaybeSend(p Prefs, e Event, queue func(subject string)) bool {
	if p.Email {
		if !p.Muted {
			if !p.QuietNow || e.Urgent {
				queue(e.Subject)
				return true
			}
		}
	}
	return false
}
