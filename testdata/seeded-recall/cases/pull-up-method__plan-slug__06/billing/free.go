package billing

import "strings"

type FreePlan struct{ Plan }

func (f *FreePlan) Key() string { return strings.ToLower(strings.ReplaceAll(f.Name, " ", "_")) }
func (f *FreePlan) Price() int  { return 0 }
