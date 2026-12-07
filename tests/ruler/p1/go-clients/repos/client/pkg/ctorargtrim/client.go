// Package ctorargtrim: as ctorarg, and the constructor trims the slashes of its parameter.
package ctorargtrim

import (
	"context"
	"fmt"
	"net/http"
	"os"
	"strings"
)

type client struct {
	BaseURL string
	HTTP    *http.Client
}

func newClient(baseURL string, httpClient *http.Client) *client {
	return &client{BaseURL: strings.TrimRight(baseURL, "/"), HTTP: httpClient}
}

func (c *client) do(ctx context.Context, method, path string) error {
	req, err := http.NewRequestWithContext(ctx, method, c.BaseURL+path, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTP.Do(req)
	return err
}

func (c *client) CreateBlob(ctx context.Context, owner, repo string) error {
	path := fmt.Sprintf("/ctorargtrim/repos/%s/%s/git/blobs", owner, repo)
	return c.do(ctx, http.MethodPost, path)
}

func Run(ctx context.Context) error {
	gh := newClient(os.Getenv("CTORARGTRIM_API_URL"), &http.Client{})
	return gh.CreateBlob(ctx, "o", "r")
}
