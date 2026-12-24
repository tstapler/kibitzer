package alert

import "m/mailer"

func Alert(to string) error { return sendNotice(to, "alert", "disk full") }

func sendNotice(to, subj, body string) error { return mailer.Deliver(to, subj, body) }
