package org

func Names(es []Person) []string {
	var out []string
	for _, e := range es {
		if e.Adult() {
			out = append(out, e.Full())
		}
	}
	return out
}
