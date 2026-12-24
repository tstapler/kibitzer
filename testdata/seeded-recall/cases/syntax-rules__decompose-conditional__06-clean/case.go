package parking

import "time"

func passHolderFee(mins int) int {
	if mins <= 600 {
		return 0
	}
	extra := (mins - 600 + 59) / 60
	return extra * 200
}

func walkUpFee(mins int) int {
	hours := (mins + 59) / 60
	fee := hours * 350
	if hours > 6 {
		fee = 6*350 + (hours-6)*150
	}
	if fee > 4000 {
		fee = 4000
	}
	return fee
}

// Fee returns the parking fee in cents.
func Fee(in, out time.Time, monthlyPass bool) int {
	mins := int(out.Sub(in).Minutes())
	if monthlyPass {
		return passHolderFee(mins)
	}
	return walkUpFee(mins)
}
