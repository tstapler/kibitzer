package people

import "fmt"

type Name struct{ First, Last string }

type Contact struct {
	Email string
	Phone string
}

type Address struct{ Street, City string }

func Register(n Name, c Contact, a Address) string {
	return fmt.Sprintf("%s %s <%s> %s, %s, %s", n.First, n.Last, c.Email, c.Phone, a.Street, a.City)
}
