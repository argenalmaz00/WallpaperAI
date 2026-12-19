// Patched build of upstream src/tokenizers/vocab/vocab.cpp.
//
// Upstream embeds the tokenizer JSON files as multi-megabyte C++ byte arrays
// (umt5.hpp alone is 43 MB of hex text), which makes MSVC abort with C1060
// "compiler is out of heap space" on low-memory machines. The arrays are
// extracted to binary files by scripts/gen_vocab_data.py and loaded here at
// runtime from <directory of stable-diffusion.dll>\vocab_data\<array>.bin.
#include "vocab.h"

#include <cstdio>
#include <string>

#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#endif

static std::string load_vocab_asset(const char* name) {
#ifdef _WIN32
    HMODULE mod = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                                GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&load_vocab_asset), &mod)) {
        return std::string();
    }
    wchar_t path[MAX_PATH];
    DWORD n = GetModuleFileNameW(mod, path, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) {
        return std::string();
    }
    std::wstring base(path, n);
    size_t slash = base.find_last_of(L"\\/");
    base = (slash == std::wstring::npos) ? std::wstring() : base.substr(0, slash + 1);
    std::wstring wname;
    for (const char* p = name; *p; ++p) {
        wname.push_back(static_cast<wchar_t>(static_cast<unsigned char>(*p)));
    }
    std::wstring full = base + L"vocab_data\\" + wname + L".bin";
    FILE* f = _wfopen(full.c_str(), L"rb");
    if (!f) {
        return std::string();
    }
    _fseeki64(f, 0, SEEK_END);
    long long size = _ftelli64(f);
    _fseeki64(f, 0, SEEK_SET);
    std::string out;
    if (size > 0 && size < (512LL << 20)) {
        out.resize(static_cast<size_t>(size));
        if (fread(&out[0], 1, static_cast<size_t>(size), f) != static_cast<size_t>(size)) {
            out.clear();
        }
    }
    fclose(f);
    return out;
#else
    (void)name;
    return std::string();
#endif
}

std::string load_clip_merges() {
    return load_vocab_asset("clip_merges_utf8_c_str");
}

std::string load_qwen2_merges() {
    return load_vocab_asset("qwen2_merges_utf8_c_str");
}

std::string load_mistral_merges() {
    return load_vocab_asset("mistral_merges_utf8_c_str");
}

std::string load_mistral_vocab_json() {
    return load_vocab_asset("mistral_vocab_json_utf8_c_str");
}

std::string load_t5_tokenizer_json() {
    return load_vocab_asset("t5_tokenizer_json_str");
}

std::string load_umt5_tokenizer_json() {
    return load_vocab_asset("umt5_tokenizer_json_str");
}

std::string load_gemma_merges() {
    return load_vocab_asset("gemma_merges_utf8_c_str");
}

std::string load_gemma_vocab_json() {
    return load_vocab_asset("gemma_vocab_json_utf8_c_str");
}
