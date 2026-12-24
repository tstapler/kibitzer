package store

import "database/sql"

type Account struct {
	ID   int64
	Name string
}

func ActiveAccounts(db *sql.DB, region string) []Account {
	rows, _ := db.Query("SELECT id, name FROM accounts WHERE active AND region = ?", region)
	defer rows.Close()
	var out []Account
	for rows.Next() {
		var a Account
		if err := rows.Scan(&a.ID, &a.Name); err != nil {
			continue
		}
		out = append(out, a)
	}
	return out
}
