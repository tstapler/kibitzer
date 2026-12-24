package people

import "fmt"

func Register(first, last, email, phone, street, city string) string {
	return fmt.Sprintf("%s %s <%s> %s, %s, %s", first, last, email, phone, street, city)
}
