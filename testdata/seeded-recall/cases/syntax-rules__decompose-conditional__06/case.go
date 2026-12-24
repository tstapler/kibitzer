package parking

import "time"

// Fee returns the parking fee in cents.
func Fee(in, out time.Time, monthlyPass bool) int {
	mins := int(out.Sub(in).Minutes())
	fee := 0
	if monthlyPass {
		if mins > 600 {
			extra := (mins - 600 + 59) / 60
			fee = extra * 200
		}
	} else {
		hours := (mins + 59) / 60
		fee = hours * 350
		if hours > 6 {
			fee = 6*350 + (hours-6)*150
		}
		if fee > 4000 {
			fee = 4000
		}
	}
	return fee
}
