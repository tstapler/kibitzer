package wiki

type ACL struct {
	owner   string
	editors map[string]bool
	locked  bool
}

func (a *ACL) Grant(u string)  { a.editors[u] = true }
func (a *ACL) Revoke(u string) { delete(a.editors, u) }
func (a *ACL) Lock()           { a.locked = true }
func (a *ACL) CanEdit(u string) bool {
	return !a.locked && (u == a.owner || a.editors[u])
}
