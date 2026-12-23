package b

type Base struct{ N int }

type Derived struct{ Base }

func (d *Derived) Bump() {
	d.N++
}

func Helper() {
	Open()
}

func Open() {}

func unexported() {}
