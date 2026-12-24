package garage

type Vehicle struct {
	Plate string
	Km    int
}

func (v *Vehicle) Drive(n int) { v.Km += n }
