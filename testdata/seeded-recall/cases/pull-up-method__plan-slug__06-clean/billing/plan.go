package billing

import "strings"

type Plan struct{ Name string }

func (p *Plan) Key() string { return strings.ToLower(strings.ReplaceAll(p.Name, " ", "_")) }
