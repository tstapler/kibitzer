package shipping

import "fmt"

func NewLabel(name, street, city, state, zip, country string, weightGrams, lengthCm, widthCm int, express bool) string {
	svc := "ground"
	if express {
		svc = "express"
	}
	return fmt.Sprintf("%s\n%s\n%s, %s %s\n%s\n%dg %dx%d %s", name, street, city, state, zip, country, weightGrams, lengthCm, widthCm, svc)
}
