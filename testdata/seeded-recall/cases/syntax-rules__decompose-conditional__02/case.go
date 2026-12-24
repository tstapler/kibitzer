package signup

import (
	"fmt"
	"strings"
)

type Form struct {
	Email, Password, Name string
	Age                   int
	AcceptedTerms         bool
}

// Check returns the validation problems for the form.
func Check(f Form) []string {
	var problems []string
	if strings.Contains(f.Email, "@") && len(f.Email) > 5 && !strings.HasPrefix(f.Email, "@") && len(f.Password) >= 10 && f.AcceptedTerms && f.Age >= 13 {
		if f.Age < 18 {
			problems = append(problems, "parental consent required")
			problems = append(problems, fmt.Sprintf("welcome %s, limited account", f.Name))
		}
		if strings.EqualFold(f.Password, f.Name) {
			problems = append(problems, "password must not equal name")
		}
	} else {
		if !strings.Contains(f.Email, "@") {
			problems = append(problems, "email invalid")
		}
		if len(f.Password) < 10 {
			problems = append(problems, "password too short")
		}
		if !f.AcceptedTerms {
			problems = append(problems, "terms not accepted")
		}
		if f.Age < 13 {
			problems = append(problems, "too young")
		}
	}
	return problems
}
