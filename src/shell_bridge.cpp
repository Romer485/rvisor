// Lightweight Windows SDK adapter. Rvisor's state, editing and rendering remain Rust.
// Native interactive services are instantiated only after the user invokes them.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <commdlg.h>
#include <shobjidl.h>
#include <shellapi.h>
#include <roapi.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Storage.h>
#include <winrt/Windows.ApplicationModel.DataTransfer.h>
#include <algorithm>
#include <cmath>
using namespace winrt;
using namespace winrt::Windows::Storage;
using namespace winrt::Windows::ApplicationModel::DataTransfer;
static DataTransferManager share_manager{nullptr};
static event_token share_token{};
static bool ro_initialized = false;

static fire_and_forget provide_file(hstring path, DataRequest request) {
    auto deferral = request.GetDeferral();
    try {
        auto file = co_await StorageFile::GetFileFromPathAsync(path);
        auto items = single_threaded_vector<IStorageItem>();
        items.Append(file);
        request.Data().Properties().Title(file.Name());
        request.Data().RequestedOperation(DataPackageOperation::Copy);
        request.Data().SetStorageItems(items);
    } catch (...) {
        try { request.FailWithDisplayText(L"No se pudo preparar el archivo para compartir."); } catch (...) {}
    }
    try { deferral.Complete(); } catch (...) {}
}
extern "C" void rv_share_release() noexcept {
    if (share_manager) {
        try { share_manager.DataRequested(share_token); } catch (...) {}
        share_manager = nullptr;
    }
    if (ro_initialized) { RoUninitialize(); ro_initialized = false; }
}
extern "C" HRESULT rv_share(HWND hwnd, wchar_t const* path) noexcept {
    try {
        if (!ro_initialized) {
            check_hresult(RoInitialize(RO_INIT_SINGLETHREADED));
            ro_initialized = true;
        }
        if (share_manager) {
            share_manager.DataRequested(share_token);
            share_manager = nullptr;
        }
        auto interop = get_activation_factory<DataTransferManager, IDataTransferManagerInterop>();
        DataTransferManager manager{nullptr};
        check_hresult(interop->GetForWindow(hwnd, guid_of<DataTransferManager>(), put_abi(manager)));
        share_token = manager.DataRequested([file_path = hstring(path)](DataTransferManager const&, DataRequestedEventArgs const& args) {
            try { provide_file(file_path, args.Request()); } catch (...) {}
        });
        share_manager = manager;
        check_hresult(interop->ShowShareUIForWindow(hwnd));
        return S_OK;
    } catch (...) { return to_hresult(); }
}

extern "C" HRESULT rv_recycle(HWND owner, wchar_t const* path) noexcept {
    try {
        com_ptr<IFileOperation> op;
        check_hresult(CoCreateInstance(CLSID_FileOperation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(op.put())));
        check_hresult(op->SetOwnerWindow(owner));
        // Never call a permanent-delete fallback; force the Recycle Bin.
        check_hresult(op->SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOERRORUI | FOFX_EARLYFAILURE));
        com_ptr<IShellItem> item;
        check_hresult(SHCreateItemFromParsingName(path, nullptr, IID_PPV_ARGS(item.put())));
        check_hresult(op->DeleteItem(item.get(), nullptr));
        check_hresult(op->PerformOperations());
        BOOL aborted=FALSE;
        check_hresult(op->GetAnyOperationsAborted(&aborted));
        return aborted ? HRESULT_FROM_WIN32(ERROR_CANCELLED) : S_OK;
    } catch (...) { return to_hresult(); }
}

extern "C" int rv_print(HWND owner, wchar_t const* title, unsigned char const* bgra, int width, int height) noexcept {
    if (!bgra || width <= 0 || height <= 0) return -1;
    PRINTDLGW dlg{};
    dlg.lStructSize=sizeof(dlg); dlg.hwndOwner=owner;
    dlg.Flags=PD_RETURNDC|PD_NOPAGENUMS|PD_NOSELECTION|PD_USEDEVMODECOPIESANDCOLLATE|PD_HIDEPRINTTOFILE;
    dlg.nMinPage=dlg.nMaxPage=dlg.nFromPage=dlg.nToPage=dlg.nCopies=1;
    if (!PrintDlgW(&dlg)) {
        if (dlg.hDevMode) GlobalFree(dlg.hDevMode);
        if (dlg.hDevNames) GlobalFree(dlg.hDevNames);
        return CommDlgExtendedError()==0 ? 0 : -1;
    }
    HDC dc=dlg.hDC;
    int result=-1;
    if (dc) {
        int pw=GetDeviceCaps(dc,HORZRES), ph=GetDeviceCaps(dc,VERTRES);
        if (pw>0 && ph>0) {
            double s=std::min(pw*0.94/width,ph*0.94/height);
            int dw=std::max(1,(int)std::round(width*s)),dh=std::max(1,(int)std::round(height*s));
            DOCINFOW doc{};doc.cbSize=sizeof(doc);doc.lpszDocName=title;
            BITMAPINFO bmi{};bmi.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
            bmi.bmiHeader.biWidth=width;bmi.bmiHeader.biHeight=-height;bmi.bmiHeader.biPlanes=1;
            bmi.bmiHeader.biBitCount=32;bmi.bmiHeader.biCompression=BI_RGB;
            if (StartDocW(dc,&doc)>0) {
                if (StartPage(dc)>0) {
                    SetStretchBltMode(dc,HALFTONE);SetBrushOrgEx(dc,0,0,nullptr);
                    int lines=StretchDIBits(dc,(pw-dw)/2,(ph-dh)/2,dw,dh,0,0,width,height,bgra,&bmi,DIB_RGB_COLORS,SRCCOPY);
                    if (lines!=GDI_ERROR && lines!=0 && EndPage(dc)>0 && EndDoc(dc)>0) result=1;
                    else AbortDoc(dc);
                } else AbortDoc(dc);
            }
        }
        DeleteDC(dc);
    }
    if (dlg.hDevMode) GlobalFree(dlg.hDevMode);
    if (dlg.hDevNames) GlobalFree(dlg.hDevNames);
    return result;
}
