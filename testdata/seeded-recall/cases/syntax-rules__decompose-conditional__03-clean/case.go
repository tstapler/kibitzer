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

func mayUseConsole(u User, now time.Time) bool {
	privileged := u.Role == "admin" || u.Role == "owner"
	recentlyActive := now.Sub(u.LastLogin) < 30*24*time.Hour
	return privileged && !u.Suspended && recentlyActive
}

func grant(u User) Result {
	return Result{
		Allowed: true,
		Reason:  "role permitted",
		Audit:   []string{"granted:" + u.Role, "last-login:" + u.LastLogin.Format(time.RFC3339)},
	}
}

func deny(u User) Result {
	r := Result{Reason: "denied", Audit: []string{"denied:" + u.Role}}
	if u.Suspended {
		r.Audit = append(r.Audit, "suspended")
	}
	return r
}

// Decide evaluates access to the admin console.
func Decide(u User, now time.Time) Result {
	if mayUseConsole(u, now) {
		return grant(u)
	}
	return deny(u)
}
