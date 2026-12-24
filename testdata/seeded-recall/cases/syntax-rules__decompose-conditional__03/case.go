package access

import "time"

type User struct {
	Role      string
	Suspended bool
	LastLogin time.Time
}

type Result struct {
	Allowed bool
	Reason  string
	Audit   []string
}

// Decide evaluates access to the admin console.
func Decide(u User, now time.Time) Result {
	var r Result
	if (u.Role == "admin" || u.Role == "owner") && !u.Suspended && now.Sub(u.LastLogin) < 30*24*time.Hour {
		r.Allowed = true
		r.Reason = "role permitted"
		r.Audit = append(r.Audit, "granted:"+u.Role)
		r.Audit = append(r.Audit, "last-login:"+u.LastLogin.Format(time.RFC3339))
	} else {
		r.Reason = "denied"
		r.Audit = append(r.Audit, "denied:"+u.Role)
		if u.Suspended {
			r.Audit = append(r.Audit, "suspended")
		}
	}
	return r
}
