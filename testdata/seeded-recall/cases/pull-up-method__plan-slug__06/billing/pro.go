package billing

import "strings"

type ProPlan struct{ Plan }

func (p *ProPlan) Key() string { return strings.ToLower(strings.ReplaceAll(p.Name, " ", "_")) }
func (p *ProPlan) Price() int  { return 20 }
