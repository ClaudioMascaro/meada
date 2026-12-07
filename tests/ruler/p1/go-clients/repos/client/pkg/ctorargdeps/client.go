// Package ctorargdeps: as ctordeps, with two callers of the constructor, which trims its
// parameter.
package ctorargdeps

import (
	"context"
	"fmt"
	"net/http"
	"os"
	"strings"
)

type client struct {
	BaseURL string
	Token   string
	HTTP    *http.Client
}

type deps struct {
	baseURL string
	token   string
}

func newClient(baseURL, token string, httpClient *http.Client) *client {
	if httpClient == nil {
		httpClient = &http.Client{}
	}
	return &client{
		BaseURL: strings.TrimRight(baseURL, "/"),
		Token:   token,
		HTTP:    httpClient,
	}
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
	path := fmt.Sprintf("/ctorargdeps/repos/%s/%s/git/blobs", owner, repo)
	return c.do(ctx, http.MethodPost, path)
}

func review(ctx context.Context, d deps) error {
	gh := newClient(d.baseURL, d.token, nil)
	return gh.CreateBlob(ctx, "o", "r")
}

func analyze(ctx context.Context, d deps) error {
	gh := newClient(d.baseURL, d.token, nil)
	return gh.CreateBlob(ctx, "o", "r")
}

func Run(ctx context.Context) error {
	d := deps{baseURL: os.Getenv("CTORARGDEPS_API_URL"), token: os.Getenv("TOKEN")}
	if err := review(ctx, d); err != nil {
		return err
	}
	return analyze(ctx, d)
}
