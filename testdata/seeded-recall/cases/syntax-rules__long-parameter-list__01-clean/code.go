package shipping

import "fmt"

type Address struct {
	Name, Street, City, State, Zip, Country string
}

type Parcel struct {
	WeightGrams, LengthCm, WidthCm int
	Express                        bool
}

func NewLabel(to Address, p Parcel) string {
	svc := "ground"
	if p.Express {
		svc = "express"
	}
	return fmt.Sprintf("%s\n%s\n%s, %s %s\n%s\n%dg %dx%d %s",
		to.Name, to.Street, to.City, to.State, to.Zip, to.Country,
		p.WeightGrams, p.LengthCm, p.WidthCm, svc)
}
