package flags

var enabled []string

func Enable(fs ...string) { enabled = append(enabled, fs...) }

func Has(f string) bool {
	for _, e := range enabled {
		if e == f {
			return true
		}
	}
	return false
}
