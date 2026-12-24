package alert

import "m/mailer"

func Alert(to string) error { return mailer.Deliver(to, "alert", "disk full") }
