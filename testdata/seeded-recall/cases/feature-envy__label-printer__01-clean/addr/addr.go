package addr

type Address struct {
	Name, Street, City, State, Zip, Country string
}

func (a *Address) Render() string {
	s := a.Name + "\n" + a.Street + "\n" + a.City + ", " + a.State + " " + a.Zip
	if a.Country != "US" {
		s += "\n" + a.Country
	}
	return s
}
