package authz

type User struct {
	Active bool
	Roles  []string
	Org    string
}

type Doc struct {
	Org      string
	Archived bool
	Owner    string
	Shared   map[string]bool
}

func CanEdit(u *User, uid string, d *Doc) bool {
	if u == nil || d == nil || !u.Active {
		return false
	}
	if u.Org != d.Org || d.Archived {
		return false
	}
	if d.Owner == uid || d.Shared[uid] {
		return true
	}
	return hasRole(u, "admin")
}

func hasRole(u *User, role string) bool {
	for _, r := range u.Roles {
		if r == role {
			return true
		}
	}
	return false
}
