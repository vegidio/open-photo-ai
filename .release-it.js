// JavaScript rather than JSON because the changelog writer takes its template partials as functions.
export default {
    plugins: {
        '@release-it/conventional-changelog': {
            header: '',
            preset: {
                name: 'conventionalcommits',
                types: [
                    { type: 'feat', section: 'New Features' },
                    { type: 'refactor', section: 'Improvements' },
                    { type: 'perf', section: 'Improvements' },
                    { type: 'fix', section: 'Bug Fixes' },
                    { type: 'docs', section: 'Documentation' },
                ],
            },
            // No version heading: the GitHub release this is the body of already has the version as its title.
            writerOpts: {
                headerPartial: () => '',
            },
            infile: 'CHANGELOG.md',
        },
    },
    git: {
        requireCleanWorkingDir: false,
        requireUpstream: false,
        commit: false,
        tag: false,
        push: false,
    },
    increment: false,
};
