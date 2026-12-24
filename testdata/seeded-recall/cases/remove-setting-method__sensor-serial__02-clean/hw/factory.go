package hw

func Make(serial string) *Sensor { return &Sensor{serial: serial, unit: "C"} }
