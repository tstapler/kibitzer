package flags

var Enabled []string

func Has(f string) bool {
	for _, e := range Enabled {
		if e == f {
			return true
		}
	}
	return false
}
