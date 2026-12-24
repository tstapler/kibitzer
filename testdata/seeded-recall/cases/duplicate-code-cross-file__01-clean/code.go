package report

type Row struct {
	Status string
	Amount float64
}

type Summary struct {
	Count   int
	Skipped int
	Total   float64
	Max     float64
	Mean    float64
}

func SummarizeOrders(rows []Row) Summary {
	return summarize(rows)
}
