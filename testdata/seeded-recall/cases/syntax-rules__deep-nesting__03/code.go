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
	if u != nil && d != nil {
		if u.Active {
			if u.Org == d.Org {
				if !d.Archived {
					if d.Owner == uid || d.Shared[uid] {
						return true
					}
					for _, r := range u.Roles {
						if r == "admin" {
							return true
						}
					}
				}
			}
		}
	}
	return false
}
